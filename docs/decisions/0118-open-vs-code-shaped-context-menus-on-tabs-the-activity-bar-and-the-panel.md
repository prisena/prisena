# ADR-0118: Open VS Code-shaped context menus on Tabs, the Activity Bar and the Panel

- **Status:** Proposed 2026-09-09; implemented the same day behind the
  frontend gates (`bun run build`, 1477 frontend tests across 131 files,
  `git diff --check`) and a Browser Mock smoke in light and dark; native
  WKWebView acceptance pending
- **Amends:** the Shell surfaces of ADR-0095 (Activity Bar) and ADR-0096
  (editor Tabs), the Structural Breadcrumb strip of ADR-0035/ADR-0109, and the
  Tool Dock's Bottom Panel strip of ADR-0034/ADR-0040, which had no
  `contextmenu` handling and so showed the WebView's own menu
- **Preserves:** the Workspace reducer's ownership of Tab transitions, the
  pure Tool Dock Layout module's ownership of every layout transition, the
  Radix seam of ADR-0094, i18n copy in the typed catalog, and the strip's own
  close rule for a busy Tab
- **Relates to:** ADR-0031, ADR-0032, ADR-0094, ADR-0095, ADR-0096, ADR-0117

## Context

A right-click anywhere in Prisena reached the WebView, which answered with
its own menu — Reload, Inspect Element — because nothing in the Shell
listened for `contextmenu`. The owner asked for the menus Code-OSS shows,
with the editor Tabs and the Activity Bar first, and named the local
Code-OSS `1.136.2` checkout as the reference.

Upstream's design has three parts. `ContextMenuHandler` owns one menu per
window: it refuses an empty one, remembers where focus was, blocks the mouse
under the menu, closes on Escape, on blur and on an outside press, and hands
focus back on hide. The `Menu` widget draws it — 13px type in a
`cornerRadius-large` container, 24px items inset 4px with a 2em check column,
5px separators, a chevron for a submenu, a selection border for the keyboard
only — in the theme's `menu.*` colours, which the 2026 themes Prisena already
reads define as an accent-tinted selection over the Action surface. Menu
registrations then decide what each surface offers: `EditorTitleContext` for
a Tab, `EditorTabsBarContext` for the strip beside the Tabs, the composite
bar's list of checked view containers plus layout actions for the Activity
Bar, and Panel Position, Align Panel and Hide Panel for the Panel title.

Two of those parts were open questions here. Tauri could show a native
macOS menu, but the Shell is a VS Code-shaped HTML surface whose Browser
Mock is the presentation evidence every ADR since ADR-0031 has relied on,
and a native menu can neither appear there nor be styled to the Shell. And
several upstream entries name actions Prisena does not own: Keep Open and
Pin (no Preview/Pinned partition, per the glossary's Workbench Tab Group),
Reveal in Finder and Reveal in Explorer View (no native reveal command, no
Explorer reveal), Split as a copy (Prisena's `splitTab` moves the Tab, as
its strip button and edge drop already do), a new Window, Activity Bar
position and size, and the side bar's side.

## Decision

The Shell gains one Window-level context menu host, mounted inside the
Inspector Workbench, drawn by the Radix menu the Shell's dropdowns already
use and styled after `getMenuWidgetCSS` through new `--menu-*` tokens read
from the 2026 themes' `menu.*` ids. The host stops every `contextmenu` in the
document except on editable text, which keeps the WebView's Paste and
spelling entries until Prisena has an input menu of its own. A request names
its anchor — upstream's 2px block at the pointer, or the element a Shift+F10
or Context Menu key asked on — its entries, an accessible label, and where
focus returns; a keyboard request also lands on the first item.

Menus are declarative entries — action, toggle, submenu, separator — built
by pure functions from the surface's state and the actions it already
dispatches, and joined by upstream's `Separator.join` rule. Each builder is
one upstream registration read against what Prisena can do, with the
upstream group order kept and an entry omitted rather than drawn dead when
Prisena has no action for it:

- An editor Tab: Close, Close Others, Close to the Right, Close All, using
  the strip's own rule for which Tabs may close now; Copy Path for a source
  the Tab can name; Split Right and a Split & Move submenu of Split Up,
  Down, Left, Right and Move to Other Column — every split moving the Tab,
  and disabled for a Pane's last Tab as upstream disables Close Others in a
  group of one.
- The strip beside the Tabs: Split Up, Down, Left, Right for the active Tab.
- The Route strip: Copy Path and Copy Name, then Open Query. Upstream gives
  the breadcrumb bar no menu of its own — `breadcrumbsControl.ts` contributes
  one entry, Copy Breadcrumbs Path, into the Tab's `EditorTitleContext` — so
  this menu is Prisena's, built on upstream's group and its Copy Path label.
  Copy Relative Path has no honest Prisena form: a Tab opened through the
  picker has no Workspace Root to be relative to, and a Root can be closed
  while its Tabs stay open, so the name takes that slot. Both menus that name
  a source share one copy group, so the Tab and its Route strip cannot come to
  disagree about what can be copied. Open Query is offered only to a File Tab,
  which is the only Tab that owns a File-or-Query Route, and is disabled on a
  Tab already at that root; a Run Tab's Quick Navigation offers it no Query
  either. The Revision root and the target's structure stay in the Quick
  Navigation picker the last crumb opens.
- The Activity Bar: Explorer, Connections and Data generator with a check on
  the one showing, choosing another switching to it (upstream's
  check-marks-the-current idiom, since Prisena's Activities cannot be
  unpinned), then a Primary Side Bar toggle.
- The Bottom Panel's tab strip: a toggle per Tool View the Panel can show,
  the last showing one protected as upstream protects the last pinned
  composite; Panel Position (Left, Right, Bottom) and Align Panel (Left,
  Right, Center, Justify) with the current choice checked; Maximize or
  Restore Panel Size; Close Panel. Every entry dispatches a Tool Dock
  Layout transition.

The Route strip also stops taking a text selection, as upstream's
`.monaco-breadcrumbs` does: it is a row of controls rather than prose, and a
click or a drag across it must not leave a highlight behind. Its path and its
name now leave through the strip's own menu instead of through a hand
selection.

`user-select: none` alone is not enough, because Prisena keeps evidence text
selectable and upstream does not. Faced with a point it may not select, the
engine looks past the strip for the nearest selectable text and selects a word
there, so double-clicking a breadcrumb highlighted a word in the page beneath
it; upstream never meets this, because its whole workbench refuses selection
and there is nothing nearby to reach. The strip cannot refuse that press
itself — by the time it is delivered the engine has retargeted it away, so a
listener on the strip never sees it — so one Window-level guard compares the
pointer against every marked region and prevents the repeat press only.
Marked regions carry one attribute that both the CSS rule and the guard read,
so a region cannot end up with one and not the other, and the first press
still focuses and activates whatever is under it.

## Consequences

A right-click on the surfaces the owner named, and on the Panel, opens the
upstream-shaped menu; a right-click anywhere else in the Shell now shows
nothing rather than the WebView's menu. The menu is keyboard-complete
through Radix — arrows, Home/End, Enter, Escape, Right and Left into and
out of a submenu — and announces items, checked items and submenus with
their upstream roles. The Activity Bar takes two more props for the
Primary Side Bar toggle. `docs/UPSTREAM_VSCODE.md` records the inputs.

Not in this decision: a menu for text fields (upstream's Cut/Copy/Paste
menu), Explorer rows, the Status Bar and Tool View headers; Reveal in
Finder; native macOS menus through Tauri; and keybinding labels, since the
Shell binds no shortcut to these actions. Nor is upstream's workbench-wide
refusal of text selection, which would decide for every evidence surface at
once whether its values can still be selected by hand.

## 2026-09-09 WKWebView interaction correction

A fresh, temporary AppKit/WKWebView host loading the current Browser Mock
reproduced secondary-click word selection that Chromium did not: a right-click
on the breadcrumb label selected `yellow_tripdata_2025` while opening the menu.
The unprefixed `user-select` declaration was insufficient in that WebView;
the marked strip and the menu labels now also set `-webkit-user-select`.

On selectable evidence text, the captured event order was `mousedown`,
`selectstart`, then `contextmenu`. Cancelling both mouse events still let
`selectstart` select the word. The Window's DOM guard therefore tracks only a
non-editable secondary press (including Control-click), cancels its selection
start, and releases the guard on mouseup, blur or the next ordinary press.
It never clears an existing selection. Editor Pane activation also ignores
secondary or already-cancelled mouse presses.

Validation: the failing event-order regression now passes; all 1479 frontend
tests across 132 files and `bun run build` pass. The initial sandboxed full
suite could not run Xcode's icon compiler; its normal-permission rerun passed.
The Browser Mock menu smoke passed at 1440×920 and 1080×700 in light and dark,
including Shift+F10 first-item focus and an inactive Tab's unchanged selection,
with no browser console errors. The temporary WKWebView host passed breadcrumb
label and empty-strip menus, Copy Name with a native paste readback, Open Query,
suppressed secondary selection, retained left-button word selection and the
SQL editor's native context menu. These checks exercise the actual WebKit
presentation with mock data; they do not close the separate Tauri application
or native source-lifecycle acceptance gates.

## 2026-09-09 Explorer and sidebar completion

The owner clarified that the missing navigation menu was the left Explorer.
Its rows had no context-menu handler while the Window suppressed the native
menu, so a right-click produced nothing. This follow-up supersedes the initial
exclusion of Explorer rows and Sidebar Tool headers from this decision.

Explorer menus share the same Window host and declarative entry model. A file
or recognized table offers the existing focus-or-open, fresh Open and fresh
Open-to-side actions, plus Copy Path, Copy Relative Path and Copy Name.
Directory disclosure and refreshing are independent actions, including on
recognized table directories. Root headers, empty listing space and the welcome
surface offer the applicable Open Folder, Open from Connection, Refresh,
Collapse All, copy and Close Folder actions. A Root close removes discovery
only. Sidebar Tool headers expose collapse/expand, region moves and reset
through the existing Tool Dock transitions.

The virtualized tree resolves the actual clicked row without changing its
roving-focus owner or activating a source. Shift+F10 and the Context Menu key
address the focused row. Menus retain the existing unavailable/stale/removing
gates and use opaque Root/Entry references for every source operation; displayed
paths are only copied. The same file admission helper serves the primary row
action and its menu. No rename, delete, source write or native capability is
added.

The Browser Mock reproduction changed from no menu to the correct row menu.
Focused checks cover menu construction without activation, exact opaque Open
arguments, table/directory action separation, unavailable reads, busy refresh,
Root close and display-path copying. The full frontend suite passes 1484 tests
across 133 files, and the production build passes. Browser interaction checks
exercise Open Folder from the welcome menu, fresh Open to the side, directory
expansion, Root refresh, Root close with all three Tabs retained, keyboard
first-item focus, empty-space menus and Sidebar header collapse/restore.
The expanded Explorer menu fits 1440×920 and 1080×700 in light and dark,
with no browser console errors.
A temporary WKWebView host also opens the left Explorer's welcome and file
menus with no secondary-click text selection. These are frontend and mock
presentation checks, not native source-lifecycle acceptance.

## 2026-09-09 Query the Explorer target directly

The owner additionally requested one action that queries the current file and
produces a SELECT-all Run. Explorer now offers Query Current File, or Query
Current Table for a recognized table target. The entry carries a fixed
`selectAll` intent through `WorkspaceEntryActivationOptions` and its replayable
Opening origin. It sends no SQL or display path through native discovery;
ordinary opaque-reference activation resolves the target first.

An exact-revision File Tab is reused without replacing its SQL draft. A newly
opened Session receives the Query route and `SELECT * FROM data` draft; its
frontend initialization finishes before execution. If only Run Tabs retain
the matching Session, a fresh Open supplies the required File owner while the
older Runs stay immutable. A moved Opening Tab is resolved by its published
Session identity, never by the currently active Tab. Cancellation, failed Open
or a File closed before the follow-up cannot publish a spurious Run. Failed
Open retains the query intent for explicit Retry.

The SQL editor and this shortcut share `executeSessionQuery`, which retains
the existing format-capability checks, reducer Run admission, command adapter,
and successful/failed Run transitions. The statement is exactly
`SELECT * FROM data` without an implicit `LIMIT`; the engine still drains the
query under its existing resource limits and retains only its bounded result
window. Running Query/source Open disables the shortcut; a later admission
conflict is reported instead of silently dropping the requested query. A
successful execution creates and activates one independent Run, and a failed
execution preserves previous results and uses the normal Query error surface.

Focused controller tests drive real source callbacks and reducer transitions
with injected command results: existing and unopened targets, active-Tab
changes, retained drafts/older Runs, Open failure and Retry, cancellation,
query failure, Run-only retention, busy admission and unavailable table
providers. Browser Mock interaction checks verify the menu creates a new Run
for both an already-open file and a previously unopened file, with the exact
SELECT-all Statement and source identity. Mock rows and plans are presentation
fixtures; these checks do not claim native query-data acceptance.

Final validation passes 1493 frontend tests across 134 files, the production
build and `git diff --check`. A temporary WKWebView host also shows the
query-running status followed by an activated SELECT-all Run. The new menu
entry fits the 1080×700 dark Browser Mock and supports Shift+F10, with no
browser console errors.
