# ADR-0121: Open new Tabs in the focused window, and move Tabs between existing ones

- **Status:** Implemented 2026-09-10; frontend build, frontend test suite and
  whitespace gate pass, with a Browser Mock presentation check of the Editor
  Window chrome and its Tab commands on 2026-09-10
- **Amends:** ADR-0119's Tab placement, tear-off contract and Editor Window
  chrome, and its escape of the generation controller out of the Workbench
- **Preserves:** one Root and native Workbench per Workspace owner, exact
  Session/Revision identities, immutable Runs, bounded evidence, read-only
  sources, and the existing Session close/admission rules

ADR-0119 gave a Workspace more than one window but left `activePaneId` meaning
"the Pane touched last anywhere in this Workspace". Opening a file from the main
window's Explorer or Command Center therefore put its Tab in whichever window
had been used last, usually the Editor Window that had just been opened. Upstream
opens a new editor in the active group of the *focused* window, so Prisena now
models that focus. The reducer keeps each window's own active Pane and takes an
`editor-window/focus` action naming the window the reader is in; the Editor
Window host raises it from the owner's and each child's `focus` event, and once
when a child connects, because a popup opens focused. Nothing else about Pane
memory changes, and an unknown window is refused rather than guessed at.

Tear-off asked the drag layer to decide where a new window belongs. It could
only see that the pointer had left this window's viewport, so releasing a Tab on
its own Editor Window's native title bar — outside the viewport, inside the
window — opened another window, and dragging a Tab from a child back onto the
main window opened a third. The drag layer now reports only where the pointer
was, in screen coordinates, and the host hit-tests that point against the outer
rectangle of the owner and of every connected child. Inside one of them the Tab
moves into that window's active Pane, as upstream's
`maybeCreateAuxiliaryEditorPartAt` refuses a new window for a drop still inside
one; a drop on the Tab's own window is consequently no move at all. Only a point
beyond every window opens a new one, and the placement offsets that put the
dragged Tab under the cursor moved into the host with that decision.

The same single-Tab move is now a command. An Editor Window's Tab menu offers
**Move into Main Window** beside **Move into New Window**, and **Move All Tabs
Back to Main Window** moved off the Tab and onto the Tab strip's own menu, where
upstream keeps the command that acts on the whole group. A moved Tab keeps its
Session, its SQL, its Preview and its Runs; a window emptied by the last move
out is closed by the owner's existing projection path.

An Editor Window's chrome no longer offers what it cannot do. The Tool Dock
projection now distinguishes a View the *window* does not have from one the
*active Tab* has nothing for. The Explorer is the first kind in an Editor
Window: its Primary Side Bar can never be filled, so the projection reports it
unavailable, no title-bar or Customize Layout control offers it, and not even
Reset Layout can open it on an empty 280px region. A Region the current Tab
merely has nothing for keeps its switch and stays the explicit drop destination
ADR-0045 made it. The Command Center drops the two commands that belong to the
owning window — the Workspace Root and the Explorer toggle — and keeps the Open
commands, which after the focus change land in the window that asked. The
Editor Window toolbar keeps the Workspace window's three-column grid with an
empty leading cell instead of collapsing to two, so the Command Center stays
centred on the window and the Quick Access widget still opens concentric with
it; the row still carries no drag region and no traffic-light spacer. Which of
these each window has is one described role, `workspace` or `editor`, computed
once from the existing `auxiliaryWindow` input and read as capabilities, rather
than a flag re-tested at each site that noticed it.

Behind the presentation, the Workspace owner now runs the one generation
controller and hands it to every window it presents, instead of the Workbench
running it and passing it back upward to be forwarded to children. The owner
also publishes to each Editor Window through that window's own
identity-preserving Pane projector and one memoised actions object, and the host
skips a child entirely when the new snapshot is unchanged. This is render
economy and ownership, not new authority: no window gains a Session, a Root, an
Open budget, a query gate or a second generation poller.

## Verification

- The frontend build passes and the frontend test suite passes: 1,525 tests and
  10,017 assertions across 138 files, 0 failures. `git diff --check` reports no
  whitespace errors. No Rust, native-bundle or clean-log gate was run here; the
  native shell is ADR-0122's.
- New automated coverage: reducer tests that a Tab opened while the main window
  is focused lands in the main window's active Pane and one opened while the
  Editor Window is focused lands in that window, that focusing an unknown window
  changes nothing, and that a single Tab moves main↔editor and editor↔editor
  keeping its Session identity, contracting only the emptied split group and
  leaving the other window's layout untouched. Host tests cover focus routing
  from both windows, listener removal when a child goes away, pointer
  hit-testing against the owner's rectangle, a connected child's rectangle and a
  point beyond both, the refusal to hit-test a child that has not connected, and
  the skipped publication of an unchanged snapshot. The window-role helper, the
  hidden Region controls, the two Tab-menu commands and the strip's group
  command have their own tests.
- Browser Mock, presentation evidence only. In an emulated 1,076px-wide Editor
  Window the Command Center's centre and the window's centre both measured 538px
  where the Command Center previously measured 254px; the title bar offered only
  the Bottom Panel and Secondary Side Bar switches, Customize Layout offered
  only those two, Reset Layout left the Primary Side Bar closed and rendered no
  empty Region, and Quick Access listed only the eight Open commands. The Tab
  menu showed Move into New Window and Move into Main Window; the strip menu
  showed Move All Tabs Back to Main Window; choosing Move into Main Window put
  the File Tab beside the Run Tab in the main window. There was no document-wide
  horizontal overflow, and a fresh reload of the final source produced no console
  warnings or errors. The temporary viewport override was restored.
- The Browser Mock emulates `window.open` with a same-origin iframe, which
  receives no real window focus and cannot be closed by its opener. Focus
  routing and the emptied-window close are therefore accepted from the reducer
  and host tests, not from that check. Native drag between two real WKWebView
  windows was not re-run here.

### 2026-09-10 follow-up

An Editor Window's Command Center kept opening its files in the right Pane and
the wrong window. The action closure runs in the Workspace owner's realm, so
`pick_parquet` and its seven siblings were invoked from the main window and the
system attached the sheet there, in front of a window the reader was not
looking at. Placement was never at issue — each of the eight Opens fixes its
`targetPaneId` from the focused window's active Pane before it awaits the
picker, and `session/opened` replaces the pending Tab in place — so only the
presentation moves. The eight commands now take an optional `presentingWindow`,
the native label of the window that asked. A child reports its own label as it
connects to the host; the owner reads it back for that window's Open actions
alone and omits the key entirely when there is nothing to say. The shell
honours the label only for a registered child of the calling window and
otherwise falls back to the owner, so a stale or forged label costs nothing;
that half of the contract is ADR-0122's. The label is read from
`__TAURI_INTERNALS__.metadata` behind the same guard `isTauri` uses, because
`getCurrentWindow()` dereferences that object unguarded and throws where there
is no shell at all. `pick_local_workspace_root` stays as it was: the Root
belongs to the owner, which is also the only window that offers it.

The earlier hoist of the generation controller into the owner also removed
`InspectorWorkspaceActions.syncGenerationTab`. The owner dispatches
`generation/tab-synced` itself from the one controller it holds, so no window
needs a published action to forward a snapshot it does not own; the reducer's
internal `syncGenerationTabs` helper is unchanged. It is recorded here because
it narrows an action surface every window is handed.

The frontend build passes and the frontend test suite passes: 1,528 tests and
10,030 assertions across 138 files, 0 failures. `git diff --check` reports no
whitespace errors. New automated coverage: the host stores the label a child
reports, returns null for a window that never connected, gave none or has since
gone, and drops it with the entry; `pickParquet` sends `presentingWindow` when
given one and no such key when not; and a reducer test fixes the placement
invariant this change must not disturb — an Open started against the Editor
Window's Pane lands there even when the owner regains focus while the picker is
up.

Browser Mock, and only what it can show. It has no `__TAURI_INTERNALS__` in
either realm, so the label is null there, the handshake carries null and every
mock Open sends no `presentingWindow`; there is also no native sheet to
observe. With `window.open` emulated as a same-origin iframe, the child's
Command Center still listed the eight Open commands, and **Open Parquet File…**
put its Opening Tab and then the opened File Tab in the child's own Pane,
leaving the main window's Run Tab where it was, with no console warning or
error. That the sheet now appears on the Editor Window is not evidenced here:
no native run was performed.
