# ADR-0123: Keep Tab drag a single Workspace-owned move

> [!WARNING]
> **Close policy superseded by
> [ADR-0172](0172-close-an-editor-windows-tabs-with-the-window.md).** Closing
> an Editor Window now closes its Tabs; only a Tab that cannot close then
> returns to the main window. The rest of this record remains current.

> [!WARNING]
> **Partly superseded by
> [ADR-0179](0179-read-a-pages-rows-while-the-preview-tool-is-shown.md) on
> 2026-10-13.** A move still starts no source Open or Live Read itself, but
> a Preview Tool shown in the window a Tab lands in reads the Tab's page's
> rows when the Tab holds no window of them, as a shown Preview Tool does
> anywhere. The rest of this record remains current.

**Native-window correction:** [ADR-0124](0124-manage-workspace-editor-windows-as-independent-native-windows.md)
supersedes this record's AppKit parent/child relationship. That relationship
incorrectly coupled independent desktop windows. Its dated parent-relationship
test below is historical evidence of the rejected behavior, not an acceptance
criterion to preserve. The retained Tab/Session and one-use move decisions
remain in force.

- **Status:** Implemented on 2026-09-10; complete automated gates and focused
  Browser Mock checks pass; real native pointer workflow acceptance pending
- **Amends:** [ADR-0119](0119-detach-tabs-into-workspace-owned-editor-windows.md)'s
  drag transport and presentation retirement,
  [ADR-0120](0120-use-native-title-bars-for-editor-windows.md)'s native child
  placement, and [ADR-0121](0121-open-new-tabs-in-the-focused-window-and-move-tabs-between-existing-ones.md)'s
  window hit-testing and empty-window focus cleanup
- **Preserves:** [ADR-0122](0122-create-the-main-window-once-and-deny-editor-windows-a-workbench.md)'s
  sole Workspace owner, exact Session and Revision identities, immutable Runs,
  bounded evidence, read-only sources and final-Tab Session release

The owner reported that a detached window did not behave as part of its
Workspace, did not visibly follow the dragged Tab, could not accept a Tab back
into an existing window, and appeared to copy its Tab when dragged out again.
One opened File Tab remains one viewing lifetime throughout these moves. An
Editor Window presents that Tab from the original Workspace; changing the
presentation never creates another Tab, Inspection Session or source Open.

The existing reducer already retained the Tab and Session records when moving
their Pane membership. The presentation could nevertheless look duplicated:
when a move emptied an Editor Window, the host closed the native window without
first withdrawing its last published Tab. Native close is asynchronous, so the
old child could continue displaying the Tab while its new window displayed the
same record. The host now withdraws that projection before requesting close.
Stopped hosts refuse stale child actions, and pending placement work checks
whether its Workspace and Tab still exist before proceeding.
Closing or returning a source child also revokes its outstanding placement
tokens. A final independent review reproduced a late geometry reply reopening
a Tab that had just returned to the main window. The host regression first
failed with an unexpected `open` after `restore` and `close`, then passed after
the reply also checked its still-current token. Workspace existence alone
cannot guard this path because returning the Tab intentionally keeps it alive.

There was also a separate, reproduced state error. Moving the File Tab from
Editor Window A to B leaves A empty; the host then releases A. The empty return
transition unconditionally focused the main Pane, taking the Workspace's next
Open away from B. Releasing an empty Editor Window now preserves the valid
destination focus. Closing a window that still contains Tabs continues to
return those Tabs to the main window. Neither path closes their Sessions.

## Drag and native presentation

A Tab now uses the browser's [native HTML drag session](https://developer.mozilla.org/en-US/docs/Web/API/HTML_Drag_and_Drop_API/Drag_operations), which supplies a drag
image beyond the source document and delivers drops to another document. The
Workspace owner holds one gesture controller shared with its Editor Windows.
The transfer carries an opaque, single-use token; it carries no Session,
source path or evidence. The owner validates the original Tab and Pane before
admitting the drag and again when consuming it. A successful drop consumes
that token before moving the existing Tab, so the source's later `dragend`
cannot perform a second move or create another window. Another Workspace has
no matching gesture and cannot accept it. Pane-group dragging retains its
existing document-local transport.

Drops on an existing Tab strip or Pane use its normal move or split action.
An unconsumed release outside the document asks the Workspace host to resolve
the destination. Native hit-testing uses the actual Workspace owner's and
registered children's AppKit frames together with the native pointer, in one
logical-point coordinate system. This replaces reliance on WebKit's outer
window coordinates for native destination selection. A point inside an
existing Workspace window moves the Tab there; a point beyond them opens an
Editor Window. Overlapping windows are considered in native front-to-back
order. The read-only `get_workspace_window_geometry` command resolves only
the invoking Workspace owner and its registered children. The fixed
`&at-pointer` suffix on an admitted Editor Window URL tells the shell which
placement to prepare; it carries no source identity or authority.

The shell now establishes the AppKit parent/child relationship as well as the
existing Workspace directory relationship. AppKit keeps the child above its
owner and moves it with that owner. The new window is prepared while hidden,
positioned so its Tab strip lies beneath the native pointer, clamped to the
destination display's usable frame, and then shown. Its native title bar
still owns ordinary window movement.

Closing the owning Workspace first follows its existing Open and Generator
drain rules. Once close is accepted, the shell destroys its Editor Windows and
clears their registry entries before the owner goes away; destruction retains
a cleanup fallback. Closing or emptying an Editor Window releases only that
presentation, with remaining Tabs returned to the owner. Explicitly closing a
Tab still uses the ordinary final-reference Session release. This does not
give a child a Workbench, Root or independent source authority.

## Retained viewing lifetime

Moving a Tab preserves its route, SQL draft, Preview, retained Introspect
result, pending requests, and immutable Run records. A completion already in
flight still addresses the same Tab after a move. All source and evidence
actions continue through the Workspace owner's callbacks. Already retained
Quick Look accounts remain keyed by Session and subject, with shared pending
request admission, so mounting the page in another window does not fetch the
same account again.

This is a data and ownership guarantee. Each native document still mounts its
own React/UI realm; DOM and editor-view instances can be recreated. SQL text
lives in the Session and survives the move, but CodeMirror undo history and
selection currently remain in a realm-local cache. Sharing those editing
details across realms is not implemented by this change.

Explicit fresh Open and Open Latest Revision still create their own new
Sessions and File Tabs. Explicit Query still executes and creates a new
immutable Run Tab after success. Explicit Preview and Introspect retain their
existing bounded Live Read rules. Structure projections may page evidence
already held by the native Session. Moving, returning or closing an Editor
Window starts no source Open or Live Read. Mounting a page may request a
missing projection of retained native evidence and does not reload an already
retained account.

## Verification recorded so far

The empty-window regression was executed before the fix:
`bun test tests/editor-window-state.test.ts` reported 13 passing tests and one
failure, with expected active Pane `pane-3` and actual `pane-1` after the second
detach and old-window release. The same regression passes after the fix.

`bun test tests/editor-window-state.test.ts tests/editor-window-host.test.ts`
passes 27 tests and 129 assertions on 2026-09-10. State coverage includes three
detach/return cycles with one Tab membership, unchanged Session, pending
Preview, retained Introspect and Run identity, plus completion of that original
Preview after the moves. Host coverage includes withdrawal of the old child
projection before delayed native close, stale WebKit geometry replaced by the
injected native geometry, a delayed geometry reply after owner shutdown,
single acceptance of a connected child, and rejection of stale host actions.
These are reducer and host tests; they do not exercise real native dragging.

The focused state, binding and Session I/O set also passed 104 tests and 521
assertions across `editor-window-state`, `inspector-workspace-state`,
`workspace-bindings` and `inspection-session-io`. It retains coverage of
explicit fresh Opens, successful Query Runs, final-reference Session release,
and explicit-only Page Detail reads.

The complete frontend gate passes 1,547 tests across 140 files with 10,114
assertions. The production frontend build passes. Locked Rust workspace tests
pass 801 tests with eight existing ignored tests; rustfmt and workspace
all-target Clippy with warnings denied pass. The first sandboxed attempts were
not passes: the icon test could not reach macOS actool services, and six native
bucket-discovery tests could not bind loopback sockets. The complete suites
above were rerun successfully with that local access available.

The main-thread AppKit/WebKit integration harness first failed on the missing
native parent and then passed with the repair. It exercises real hidden
NSWindows for parent ownership, pointer-relative Tab placement, menu cascade,
screen bounds and negative desktop coordinates. Hidden-window checks do not
prove a real mouse gesture.

Focused Browser Mock checks verify a File Tab moves to a child with its exact
ID and Session, while the original Run stays in the owner. An injected DOM
dragstart/drop through the real child and owner components returns that Tab
and closes the empty child. This is an event-driven presentation check, not a
physical pointer pass. The owner at 1440x920 light and 1080x700 dark, plus the
1080x691 child, have no document-wide horizontal overflow; browser logs contain
no warnings or errors. Chrome blocked a second popup invoked through the
opener from the child, and the original Tab stayed available with the expected
popup-blocked error. Browser preference overrides and diagnostic listeners
were removed afterward.

Computer Use's physical browser drag emitted dragstart with the correct MIME
but ended early with buttons=1, before reaching the target, and emitted no
dragover or drop. That interrupted gesture correctly created no new window;
it does not accept physical drag-out, drag-back, repeated drag or Escape. Those
paths, the complete four-Alignment Browser Mock matrix and rebuilt WKWebView
pointer acceptance remain pending. Earlier ADRs' dated native results do not
accept these new paths. This remains a local inspection prototype and adds no
remote or distribution acceptance.

**Later correction:** the subsequent Tab-drag investigation reproduced that
early termination in Prisena while a plain HTML drag on the same browser page
completed normally. The split overlay was intercepting the pointer above the
source Tab. Treating this symptom as a computer-use limitation was incorrect.
The source retained the same connected DOM node; making the split edges
pointer-transparent restored actual dragover/drop delivery. The additional
WebKit dispatch and native release corrections are recorded in ADR-0124 below.

The final macOS debug application was rebuilt at
`target/debug/bundle/macos/Prisena.app`, using the repository's Python 3.13
environment for the unchanged offline ORC/Generator resource verification.
Both resource verifiers pass. A built application launched and opened the
real `test-data/prisena-demo.parquet` through the native picker. After invoking
Move into New Window, Computer Use repeatedly failed with ScreenCaptureKit
`SCStreamErrorDomain -3811`, including after reconnecting by bundle identifier.
That prevents further observation of the native window handoff; the action is
not recorded as passed. The final host correction was subsequently included
in the rebuilt bundle, and its focused state/host/drag/geometry set passes 40
tests with 175 assertions. Real mouse drag and complete native lifecycle
acceptance remain pending.
