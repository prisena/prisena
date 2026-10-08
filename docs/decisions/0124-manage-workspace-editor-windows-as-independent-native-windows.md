# ADR-0124: Manage Workspace Editor Windows as independent native windows

> [!WARNING]
> **Close policy superseded by
> [ADR-0172](0172-close-an-editor-windows-tabs-with-the-window.md).** Closing
> an Editor Window now closes its Tabs; only a Tab that cannot close then
> returns to the main window. The rest of this record remains current.

- **Status:** Implemented on 2026-09-10; complete automated gates, debug bundle
  and native independent-window functional checks pass; physical pointer and
  fullscreen/tiling gesture acceptance remains separate
- **Supersedes:** ADR-0123's AppKit parent/child relationship
- **Preserves:** ADR-0119/ADR-0122's single Workspace owner and retained
  Tab/Session identities, and ADR-0123's one-use drag transaction

The owner reported that the two presentations behaved as one macOS window and
could not be arranged independently. The previous implementation had turned
Workspace ownership into `NSWindow.addChildWindow`, making movement, stacking
and system window management follow the Workspace's main window. That was the
wrong relationship. An Editor Window is now an ordinary top-level native
window; only the application directory and retained Workspace bind its data
and lifetime to the Workspace owner.

## Source comparison

The reference is the owner-supplied VS Code **1.136.2** source tree at
`/Users/qiwei.huang/Source/vscode-1.136.2`, with the version verified in its
`package.json`. The relevant source contracts are:

- `src/vs/platform/auxiliaryWindow/electron-main/auxiliaryWindow.ts:18-25`
  stores `parentId` as application metadata. Its actual `BrowserWindow` is
  acquired independently at line 87. `auxiliaryWindowsMainService.ts:95` uses
  the same standard window options as a main window; the options in
  `src/vs/platform/windows/electron-main/windows.ts:142-270` set no native
  parent. Native tabs are a separate opt-in setting at line 205.
- `src/vs/workbench/services/auxiliaryWindow/browser/auxiliaryWindowService.ts:387`
  opens auxiliary documents through the main window. Keeping a shared opener
  is therefore compatible with independent OS windows; creating a new
  Workspace or serializing/reopening a Session is unnecessary.
- `src/vs/platform/native/electron-main/nativeHostMainService.ts:335-403`
  and line 1117 route fullscreen, maximize, minimize, position and close to
  the exact native window ID. `src/vs/platform/menubar/electron-main/menubar.ts:359`
  uses the macOS Window menu role, while application commands at line 767
  route a focused auxiliary window's work to its Workspace owner.
- `src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts:1220`
  retains the existing EditorInput/group in the drag transfer; lines 1286-1297
  and 2439 consume it once. `editorTabsControl.ts:560-567` forces singleton
  inputs to move. `editorGroupView.ts:1484-1507` reuses the existing input and
  preserves view state while releasing its old display position.

Prisena follows these ownership and native-control contracts. It retains its
own explicit-close policy: closing an Editor Window returns remaining Tabs to
the main window rather than closing their read-only inspection lifetimes.

## Implementation

`native_window_management` owns the common macOS presentation policy. Workspace
and Editor Windows have normal level, independent key/main-window eligibility,
Window-menu inclusion, Mission Control management, window-cycle participation,
their own full-screen participation and tiling eligibility. They have no
AppKit parent and do not become transient, join every Space or follow another
window into its Space. Automatic native tab grouping is disabled so the OS
does not merge these native windows into its own tab container.

Window creation, registration and teardown keep their trusted labels in
`NativeWindowDirectory`. `get_workspace_window_geometry`,
`focus_workspace_window` and `close_editor_window` are called through the
Workspace owner's native adapter. Focus can restore and activate that owner's
main window or a registered Editor Window; close can destroy only that owner's
registered Editor Window. A sibling Workspace cannot be controlled through
these commands, and an Editor Window still cannot acquire a Workbench through
`CallerWorkbench`.

The frontend `WorkspaceWindowPlatform` interface groups native geometry,
focus, close and lifecycle subscription. `createEditorWindowHost` owns the
connection handshake, native-label mapping and publication of retained views.
The browser adapter keeps DOM focus/close behavior; the native adapter uses
the exact shell commands and targeted `prisena:workspace-window-event` events.
Title-bar or Window-menu activation now changes the Workspace's active Pane
without requiring a DOM focus event. A delayed child handshake respects the
native window that became active in the meantime. Destruction withdraws its
projection and returns its Tabs even if the document never sends unload.

The same admitted native pointer coordinates are carried into the popup
request and used for initial placement. Native creation no longer resamples a
mouse that may already have moved. Every asynchronous move also retains the
source Pane identity and rechecks it after native work and before publication;
closing the Session or moving that Tab elsewhere invalidates the old request.
Stopped/restarted hosts discard old subscriptions, replies and control errors.

Native application menu commands are scoped as well: Open actions go to the
focused native window's Workspace owner and carry the picker presentation
window, while Settings goes only to the focused presentation. Broadcasting
either command to every Workspace would defeat independent window management.
The standard macOS Window menu keeps its system controls.

Workspace and Editor WebViews disable background throttling. A minimized
Workspace owner still holds the one live frontend controller and can serve an
independently active Editor Window. Native Session data remains held by the
same Workbench throughout. Closing the Workspace continues to drain its Open
and Generator work, then closes its registered presentations; moving or
minimizing any one presentation does not trigger that lifetime transition.

This changes native window management, not source admission or query behavior.
Tab IDs, Sessions, retained Preview/Introspect results, Runs and pending data
requests retain their existing ownership. View instances may be remounted in
another document; component-local disclosure and CodeMirror undo state are not
made cross-document state by this decision. No layout persistence, remote
release claim or distribution acceptance is added.

## Verification

The real main-thread NSWindow regression first failed after calling the old
production presentation function because `parentWindow()` was not nil. It
passes with the new implementation and verifies distinct WindowServer IDs,
actual independent movement and resizing in both directions, independent
miniaturize/deminiaturize transitions, and closing one window without changing
the other. Fullscreen, tiling, Window-menu and cycle policies are checked on
those actual windows; this is not a physical Mission Control or fullscreen
gesture acceptance claim.

Frontend regression tests likewise first failed for missing native focus and
destruction handling, delayed connection stealing active placement, stale
source moves, and creation that lost the admitted drop point. They now cross
the same host/platform interface used by the application. The existing
singleton Tab, retained evidence, double-drop and Session close tests remain.

The complete frontend gate passes **1,566 tests** across 141 files, with
10,175 assertions (`bun test tests --timeout 30000`). The ordinary five-second
hook limit timed out while compiling the existing app icon; the rerun gives
that same native compiler check 30 seconds and changes no test content.
Locked Rust workspace tests pass **805 tests**, with eight existing ignored
tests. Rustfmt, workspace all-target Clippy with warnings denied, the production
frontend build and `git diff --check` pass. Cargo.lock is unchanged.

The debug application was rebuilt at `target/debug/bundle/macos/Prisena.app`;
the existing ORC and Generator resource verification also passes. The earlier
running demo application was closed before launching the rebuilt bundle. In
the actual WKWebView application:

- Opening `test-data/prisena-demo.parquet` creates one Session. Moving its File
  Tab to an Editor Window keeps that Session ID.
- macOS Window lists the main and Editor Windows separately, with the system
  Move & Resize, Full Screen Tile and display-move controls. The system Center
  command operates on the Editor Window.
- Selecting and minimizing main through native controls leaves the Editor
  Window active. A query in that window returns `count(*) = 6000` through the
  original Session while main remains minimized.
- Moving the File Tab out again leaves only its immutable Run in the first
  Editor Window. The second Editor Window holds the single File Tab with its
  unchanged Session and SQL draft. The native Window menu lists all three
  presentations separately.
- Move into Main Window restores and focuses the minimized main window,
  retaining the File Tab's Query route and draft, and the emptied Editor
  Window disappears from the native menu. The Run Window remains separate.
- Closing the main Workspace through macOS Close Window ends the remaining
  Run Window as well; no application process remains after the final owned
  presentations close.

These are native functional checks, in addition to the actual NSWindow
movement/resize/minimize regression. They do not claim a physical pointer
tear-off/drag-back pass, nor a fullscreen tiling or Mission Control gesture
pass. Earlier ADRs' dated or interrupted checks do not accept those remaining
gestures for this replacement model.

## Tab drag correction after the native-window recheck

The owner subsequently confirmed independent window switching but reported
that dragging a Tab out or back still failed. Menu movement was not acceptance
of either gesture. The follow-up identified separate failures along the actual
drag path:

- The split-edge overlays appeared above the source Tab at dragstart and were
  pointer targets. A real browser drag immediately ended with buttons=1 and no
  drop, even though the same source DOM node stayed connected. A plain HTML
  drag on that same page completed normally, including with the private MIME
  type. Forcing the source opacity to 1 did not help; making only the split
  edges pointer-transparent restored the full gesture. Production CSS now
  keeps those edges as geometry and visual feedback only.
- Quick movement across several nested elements could enter the final target
  and release before that element received dragover. The document adapter now
  applies its existing active-Workspace and geometry checks on dragenter as
  well as dragover. It does not accept unknown transfers unconditionally.
- Tauri's default native file-drop callback returned true even for a Tab drag
  containing no files. In locked Wry 0.55.1 this prevents draggingEntered and
  performDragOperation from reaching WKWebView's superclass. The shared
  `workspace_webview_builder` now disables that interception for both main and
  Editor Windows, so the HTML drag session reaches the real document handlers.

`native_tab_drag_dispatch` exercises the actual Tauri/Wry subclass with an
isolated NSDraggingInfo and a superclass-dispatch observer. It first failed
with zero forwards at the production builder seam. Its default-interceptor
control still records zero forwards, while the fixed main and Editor builders
each forward enter and drop. The test sends no system mouse input and opens no
user source. It is native dispatch evidence, distinct from a pointer gesture.

With the temporary browser probes removed, real browser drags passed Tab
reordering in both directions, edge splitting, and merging a Tab into another
Pane with empty-Pane contraction. The File Tab and retained Run kept their IDs,
and console warnings/errors remained empty. No synthetic drop event was used
for those checks. The owner then manually confirmed native drag-back worked,
but native tear-off still failed.

The native tear-off path had a further mismatch with the referenced VS Code
source: its existing native cursor lookup was gated behind WebKit dragend's
client/screen coordinates, buttons and dropEffect. VS Code's
`multiEditorTabsControl.ts:1286-1308` consumes the retained transfer and asks
`editorTabsControl.ts:522` for the native cursor; it does not apply those DOM
field gates. Prisena now does the same for native windows: an unconsumed,
uncanceled owner token delegates to `moveAtPointer`, and the native cursor,
actual mouse-button state and ordered window bounds decide whether to move,
create, or do nothing. Browser-only fallback keeps its DOM checks.

The release regression deliberately supplies unusable DOM fields and verifies
that a real native-pointer result still creates exactly one window; a held
native button, an inside-window point, an already consumed drop or a canceled
token cannot create another. The final frontend suite passes 1,570 tests with
10,185 assertions, the locked Rust workspace passes 805 tests with eight
existing ignored tests, and build, rustfmt and workspace all-target Clippy
pass. The debug bundle and offline resource checks pass. Final native tear-off
acceptance requires reopening this final bundle; the earlier running process
does not contain the native release change.

## Warm-window follow-up and presentation contract correction

The owner subsequently reported that tear-off worked with a noticeable delay.
An actual native menu move measured 277 ms from `window.open` to the first
paint, with 207 ms spent reaching the child connection. This was a menu-path
measurement, not a physical mouse-release latency measurement.

The working tree now prepares at most one hidden Editor Window per Workspace.
The spare loads its renderer and SQL editor module without receiving a Tab or
Session. A move assigns the existing Tab, waits for the exact retained
projection's layout commit, and presents that native window at the captured
release point. The spare is excluded from focus and the native Window menu.
Presentation failure returns the Tab; owner shutdown closes the spare as well.
This trades one idle WebView per Workspace for moving renderer startup out of
the tear-off path. It does not reopen a source or duplicate an inspection.

The owner's manual test of that build failed to tear off and displayed the
generic window-unavailable banner. The native pointer includes
`primaryButtonDown`, but the strict `EditorWindowScreenPoint` command payload
accepts only `screenX` and `screenY`. The frontend adapter sent the entire
pointer, so Serde rejected the presentation before it could show the window.
Earlier host tests normalized coordinates inside their replacement `present`
method and missed the wire mismatch. The real native adapter now constructs
the two-field position explicitly; native decoding remains strict. Regression
coverage must traverse the real adapter and assert the final command payload,
including the no-pointer menu path. The generic message no longer directs a
native user to change browser popup settings.

The pre-fix adapter reproduction failed on the extra field, and the native
decoder independently reproduced the exact unknown-field rejection. Both
the corrected wire reproduction and the existing host/drag regressions pass.
The fresh frontend suite passes 1,594 tests with 10,316 assertions. The focused
native decoder regression, build, rustfmt, and locked workspace all-target
Clippy pass. A separate `Prisena Drag Fix.app` debug bundle was built and its
offline resources verified; the existing `Prisena.app` bundle was preserved
and no running application window was operated or restarted.
The fixed warm-window build still requires a fresh manual tear-off check and
an actual latency measurement; its performance is not accepted by these tests.
